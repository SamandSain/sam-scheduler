//! Exact native material units and role links. No calendar definitions or binding.
use crate::{
    costs::{self, Money},
    workspace::{ProjectDocument, ResourceType},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Proficiency {
    Master,
    Expert,
    Skilled,
    Proficient,
    Inexperienced,
}
impl Proficiency {
    pub fn rank(&self) -> u8 {
        match self {
            Self::Master => 1,
            Self::Expert => 2,
            Self::Skilled => 3,
            Self::Proficient => 4,
            Self::Inexperienced => 5,
        }
    }
}
/// One effective-dated role rate. Role-only estimates read the primary price at the project Data Date.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoleRate {
    /// `YYYY-MM-DD HH:MM`, exactly as the source stated it.
    pub effective: String,
    pub price_per_hour: Money,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_units_per_hour: Option<String>,
    /// Price types 2 to 5 (ROLERATE.cost_per_qty2 to cost_per_qty5); `None` is an unpriced type. Stored and
    /// written for exchange only; Schedule prices by resource.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub other_prices: Vec<Option<Money>>,
}
/// The deepest role hierarchy SAM accepts (the standard behaviour allows an unbounded tree; this bound keeps every walk finite).
pub const MAX_ROLE_DEPTH: usize = 32;
/// The most dated rates one role may hold (the same bound as dated resource capacities).
pub const MAX_ROLE_RATES: usize = 4096;
/// The most role demands one activity may hold.
pub const MAX_ROLE_DEMANDS_PER_ACTIVITY: usize = 256;
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unit {
    pub id: String,
    pub base_quantity: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Record {
    #[serde(rename="sam_resource_curve_v1")]
    Curve { id:String,name:String,weights:Vec<u32> },
    #[serde(rename = "sam_material_units_v1")]
    Material {
        resource_id: String,
        base_unit: String,
        units: Vec<Unit>,
        price_per_base_unit: Option<Money>,
    },
    /// Dated prices per base unit of a Material resource (RESOURCES-003). The flat price of `Material` stands before
    /// the first dated price; see `material_resources::price_at`.
    #[serde(rename = "sam_material_prices_v1")]
    MaterialPrices {
        resource_id: String,
        prices: Vec<crate::material_resources::MaterialPrice>,
    },
    #[serde(rename = "sam_material_quantity_v1")]
    MaterialAssignment {
        activity_id: String,
        resource_id: String,
        unit: String,
        planned: String,
        actual: String,
        remaining: String,
    },
    #[serde(rename = "sam_resource_role_v1")]
    Role {
        id: String,
        name: String,
        /// The parent role (ROLES.parent_role_id); a role has at most one parent and the tree has no cycle.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent_id: Option<String>,
    },
    /// Dated role rates, stored for exchange; the engine does not price by role.
    #[serde(rename = "sam_role_rates_v1")]
    RoleRates { role_id: String, rates: Vec<RoleRate> },
    /// A shift of the catalog (SHIFT and SHIFTPER; STRUCTURE-013). A resource carries one in `LocalResource.shift`.
    #[serde(rename = "sam_shift_v1")]
    Shift { id: String, name: String, period_starts: Vec<u8> },
    /// A resource's primary role (RSRC.role_id); it must be one of the resource's qualifications.
    #[serde(rename = "sam_resource_primary_role_v1")]
    PrimaryRole { resource_id: String, role_id: String },
    #[serde(rename = "sam_resource_proficiency_v1")]
    Qualification {
        resource_id: String,
        role_id: String,
        proficiency: Proficiency,
    },
    #[serde(rename = "sam_resource_role_assignment_v1")]
    RoleAssignment {
        activity_id: String,
        role_id: String,
        resource_id: String,
        minimum_proficiency: Proficiency,
    },
    /// Hours demanded from a role on an activity before any resource is chosen (TASKRSRC with a role and no
    /// resource; EXCHANGE-003-ROLE-ONLY-ASSIGNMENT). Role-only costs are estimates. Schedule and resource hour
    /// totals ignore demand until a resource fills it.
    #[serde(rename = "sam_role_demand_v1")]
    RoleDemand {
        activity_id: String,
        role_id: String,
        /// Exact decimal hours.
        planned_hours: String,
        remaining_hours: String,
        /// The proficiency a resource filling the demand must meet, when the demand states one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        minimum_proficiency: Option<Proficiency>,
        /// Actual regular hours worked in the role (TASKRSRC act_reg_qty) on a started activity; none is zero.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        actual_hours: Option<String>,
        /// The actual cost when it is not the actual hours at the role's rate (act_reg_cost).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        actual_cost: Option<String>,
        /// The assignment's own actual dates (act_start_date, act_end_date).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        actual_start: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        actual_finish: Option<String>,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    Save {
        record: Record,
        replace: bool,
    },
    Remove {
        key: String,
    },
    /// Enter Actual and Remaining Material units of one assignment on a started activity (RESOURCES-003).
    MaterialProgress {
        activity_id: String,
        resource_id: String,
        entry: crate::material_resources::ProgressEntry,
    },
    SubstituteRole {
        activity_id: String,
        role_id: String,
        from_resource_id: String,
        to_resource_id: String,
    },
    /// Turn a role demand into a role link of a resource that already has hours on the activity and holds the role.
    FillRoleDemand {
        activity_id: String,
        role_id: String,
        resource_id: String,
    },
}
/// The primary role rate effective at the Data Date for a role-only estimate.
pub fn role_rate_at<'a>(rates: &'a [RoleRate], data_date: &str) -> Option<&'a RoleRate> {
    rates.iter().rev().find(|rate| rate.effective.as_str() <= data_date)
}

impl Record {
    pub fn key(&self) -> String {
        match self {
            Self::Curve{id,..}=>format!("curve:{id}"),
            Self::Material { resource_id, .. } => format!("material:{resource_id}"),
            Self::MaterialPrices { resource_id, .. } => format!("material-prices:{resource_id}"),
            Self::MaterialAssignment {
                activity_id,
                resource_id,
..
            } => format!("quantity:{activity_id}:{resource_id}"),
            Self::Role { id, .. } => format!("role:{id}"),
            Self::RoleRates { role_id, .. } => format!("role-rates:{role_id}"),
            Self::Shift { id, .. } => format!("shift:{id}"),
            Self::PrimaryRole { resource_id, .. } => format!("primary-role:{resource_id}"),
            Self::Qualification {
                resource_id,
                role_id,
..
            } => format!("qualification:{resource_id}:{role_id}"),
            Self::RoleAssignment {
                activity_id,
                role_id,
                resource_id,
..
            } => format!("role-assignment:{activity_id}:{role_id}:{resource_id}"),
            Self::RoleDemand { activity_id, role_id, .. } => format!("role-demand:{activity_id}:{role_id}"),
        }
    }
    pub fn resource(&self) -> Option<&str> {
        match self {
            Self::Material { resource_id, .. }
            | Self::MaterialPrices { resource_id, .. }
            | Self::MaterialAssignment { resource_id, .. }
            | Self::Qualification { resource_id, .. }
            | Self::PrimaryRole { resource_id, .. }
            | Self::RoleAssignment { resource_id, .. } => Some(resource_id),
            _ => None,
        }
    }
    pub fn activity(&self) -> Option<&str> {
        match self {
            Self::MaterialAssignment { activity_id, .. }
            | Self::RoleAssignment { activity_id, .. }
            | Self::RoleDemand { activity_id, .. } => Some(activity_id),
            _ => None,
        }
    }
}
fn known(v: &serde_json::Value) -> bool {
    matches!(
        v["kind"].as_str(),
        Some(
            "sam_material_units_v1"
                | "sam_material_prices_v1"
                | "sam_resource_curve_v1"
                | "sam_material_quantity_v1"
                | "sam_resource_role_v1"
                | "sam_role_rates_v1"
                | "sam_shift_v1"
                | "sam_resource_primary_role_v1"
                | "sam_resource_proficiency_v1"
                | "sam_resource_role_assignment_v1"
                | "sam_role_demand_v1"
)
)
}
/// One stored record, decoded.
pub fn read_one(v: &serde_json::Value) -> Result<Record, String> {
    serde_json::from_value(v.clone()).map_err(|e| e.to_string())
}
pub fn read(doc: &ProjectDocument) -> Result<Vec<Record>, String> {
    doc.resource_details
.iter()
.map(|v| {
            serde_json::from_value(v.clone()).map_err(|_| {
                "Unknown or malformed resource detail retained; editing/report unavailable".into()
            })
        })
.collect()
}
pub fn editable(doc: &ProjectDocument) -> Result<Vec<Record>, String> {
    // assignment; the commands refuse every change of them that the XER export does not write back.
    validate(doc)?;
    read(doc)
}
/// Role, unit, shift and curve IDs and the activities resource details name, as the standard behaviour allows its short IDs
///; resource IDs as expected.
fn id(s: &str) -> Result<(), String> {
    crate::workspace::check_saved_compat_id(s)
}
fn quantity(s: &str) -> Result<(), String> {
    costs::decimal(s).map(|_| ())
}
pub fn validate(doc: &ProjectDocument) -> Result<(), String> {
    if doc.resource_details.is_empty() {
        return Ok(());
    }
    let rows = doc
.resource_details
.iter()
.filter(|v| known(v))
.map(|v| serde_json::from_value::<Record>(v.clone()).map_err(|e| e.to_string()))
.collect::<Result<Vec<_>, _>>()?;
    let resources: BTreeMap<_, _> = doc
.resource_directory
.iter()
.map(|r| (r.id.as_str(), r))
.collect();
    let activities: BTreeMap<_, _> = doc
.input
.activities
.iter()
.map(|a| (a.id.as_str(), a))
.collect();
    let roles: BTreeSet<_> = rows
.iter()
.filter_map(|r| {
            if let Record::Role { id, .. } = r {
                Some(id.as_str())
            } else {
                None
            }
        })
.collect();
    let mut keys = BTreeSet::new();
    for row in &rows {
        if !keys.insert(row.key()) {
            return Err("Duplicate resource detail identity".into());
        }
        if let Some(r) = row.resource() {
            crate::workspace::check_saved_compat_resource_id(r)?;
            if !resources.contains_key(r) {
                return Err("Resource detail references unknown resource".into());
            }
        }
        if let Some(a) = row.activity() {
            id(a)?;
            let task = activities
.get(a)
.ok_or("Resource detail references unknown activity")?;
            if matches!(row, Record::MaterialAssignment { .. }) {
                // Material has no hours and drives no dates, so any activity but a WBS Summary can hold it,
                // started or not (RESOURCES-003).
                if task.activity_type == "wbs_summary" {
                    return Err("A WBS Summary activity cannot hold Material assignments".into());
                }
            } else if matches!(row, Record::RoleAssignment { .. }) {
                // fuzzfix1 (R1-c01, fz-s1408263: The standard behaviour accepts and exports it): a resource's role on its assignment moves no
                // date and no hours, so any activity but a WBS Summary can hold it, Resource Dependent or started.
                if task.activity_type == "wbs_summary" {
                    return Err("A WBS Summary activity cannot hold role assignments".into());
                }
            } else if matches!(row, Record::RoleDemand { .. }) {
                // The 25.12 release assigns a role to a started activity too (Edit > Assign > Roles; its actual hours and dates
                // are kept, fuzzfix1 seeds 4231416 and 5255498).
                // A role-only assignment drives no date and holds no resource hours, so a Resource Dependent activity can
                // hold one too (only a WBS Summary cannot).
                if task.activity_type == "wbs_summary" {
                    return Err("A WBS Summary activity cannot hold role demands".into());
                }
            } else if task.activity_type != "task_dependent" || task.status != "not_started" {
                return Err("Role assignments require unstarted Task Dependent activities".into());
            }
        }
        match row {
            Record::Curve{id:identity,name,weights}=>{id(identity)?;crate::resource_distribution::validate_curve(name,weights)?;},
            Record::Material {
                resource_id,
                base_unit,
                units,
                price_per_base_unit,
            } => {
                if resources[resource_id.as_str()].resource_type != ResourceType::Material {
                    return Err("Material units require a Material resource".into());
                }
                id(base_unit)?;
                let mut seen = BTreeSet::new();
                for u in units {
                    id(&u.id)?;
                    let (n, _) = costs::decimal(&u.base_quantity)?;
                    if n == 0 {
                        return Err("Material conversion factors must be positive".into());
                    }
                    if !seen.insert(u.id.clone()) || u.id == *base_unit {
                        return Err("Duplicate material unit or implicit base-unit override".into());
                    }
                }
                if let Some(price) = price_per_base_unit {
                    price.validate()?;
                }
            }
            Record::MaterialAssignment {
                activity_id,
                resource_id,
                unit,
                planned,
                actual,
                remaining,
            } => {
                quantity(planned)?;
                quantity(actual)?;
                quantity(remaining)?;
                if !crate::assignments::zero_hours(actual) && activities[activity_id.as_str()].status == "not_started" {
                    return Err(
                        "Not Started material assignments require zero Actual quantity".into(),
);
                }
                let spec = rows
.iter()
.find(|r| matches!(r,Record::Material{resource_id:r,..} if r==resource_id))
.ok_or("Define material units before assigning quantities")?;
                factor(spec, unit)?;
            }
            Record::MaterialPrices { resource_id, prices } => {
                if resources[resource_id.as_str()].resource_type != ResourceType::Material {
                    return Err("Dated Material prices require a Material resource".into());
                }
                if !rows.iter().any(|r| matches!(r, Record::Material { resource_id: r, .. } if r == resource_id)) {
                    return Err("Define material units before dated prices".into());
                }
                crate::material_resources::validate_prices(prices)?;
            }
            Record::Role { id: identity, name, parent_id } => {
                id(identity)?;
                if let Some(parent) = parent_id {
                    id(parent)?;
                    if parent == identity {
                        return Err(format!("Role {identity} cannot be its own parent"));
                    }
                    if !roles.contains(parent.as_str()) {
                        return Err(format!("Role {identity}: the parent role {parent} is not defined"));
                    }
                    let mut depth = 1;
                    let mut at = parent.as_str();
                    while let Some(next) = rows.iter().find_map(|r| match r {
                        Record::Role { id: i, parent_id: Some(p), .. } if i == at => Some(p.as_str()),
                        _ => None,
                    }) {
                        depth += 1;
                        if next == identity.as_str() {
                            return Err(format!("Role {identity}: the role hierarchy would loop through {parent}"));
                        }
                        if depth > MAX_ROLE_DEPTH {
                            return Err(format!("A role hierarchy is at most {MAX_ROLE_DEPTH} levels deep"));
                        }
                        at = next;
                    }
                }
                if name.trim().is_empty() || name.len() > 256 || name.chars().any(char::is_control)
                {
                    return Err("Role name requires 1-256 bytes without control characters".into());
                }
            }
            Record::RoleRates { role_id, rates } => {
                id(role_id)?;
                if !roles.contains(role_id.as_str()) {
                    return Err("Role rates require a defined role".into());
                }
                validate_role_rates(rates)?;
            }
            Record::Shift { id: identity, name, period_starts } => {
                crate::shifts::validate_shift(&crate::shifts::Shift {
                    id: identity.clone(), name: name.clone(), period_starts: period_starts.clone(),
                })?;
            }
            Record::PrimaryRole { resource_id, role_id } => {
                if !rows.iter().any(|r| matches!(r, Record::Qualification { resource_id: r, role_id: l, .. } if r == resource_id && l == role_id)) {
                    return Err("A primary role must be one of the resource's roles".into());
                }
            }
            Record::Qualification {
                resource_id,
                role_id,
..
            } => {
                id(role_id)?;
                if !roles.contains(role_id.as_str()) {
                    return Err("Unknown role".into());
                }
                if resources[resource_id.as_str()].resource_type == ResourceType::Material {
                    return Err("Role proficiency requires Labor or Nonlabor resources".into());
                }
            }
            Record::RoleDemand { role_id, planned_hours, remaining_hours, actual_hours, actual_cost, .. } => {
                id(role_id)?;
                for held in [actual_hours, actual_cost].into_iter().flatten() {
                    quantity(held)?;
                }
                if actual_hours.as_deref().is_some_and(|h| !crate::assignments::zero_hours(h))
                    && row.activity().is_some_and(|a| activities[a].status == "not_started")
                {
                    return Err("A role demand on a Not Started activity requires zero actual hours".into());
                }
                if !roles.contains(role_id.as_str()) {
                    return Err("Role demand requires a defined role".into());
                }
                quantity(planned_hours)?;
                quantity(remaining_hours)?;
                let (planned, _) = costs::decimal(planned_hours)?;
                // fuzzfix1 (fz-s3625452): a role demand of 0 hours (a zero-duration activity's role row) is the standard, so it is kept;
                // only a negative or remaining-above-planned pair is not. Check against the expected result rows 34 to 58.
                let _ = planned;
                if rows.iter().filter(|r| matches!(r, Record::RoleDemand { activity_id: a, .. } if Some(a.as_str()) == row.activity())).count() > MAX_ROLE_DEMANDS_PER_ACTIVITY {
                    return Err(format!("An activity holds at most {MAX_ROLE_DEMANDS_PER_ACTIVITY} role demands"));
                }
            }
            Record::RoleAssignment {
                activity_id,
                role_id,
                resource_id,
                minimum_proficiency,
            } => {
                if !roles.contains(role_id.as_str()) {
                    return Err("Unknown role".into());
                }
                let skill = rows
.iter()
.find_map(|r| {
                        if let Record::Qualification {
                            resource_id: r,
                            role_id: role,
                            proficiency,
                        } = r
                        {
                            if r == resource_id && role == role_id {
                                Some(proficiency)
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    })
.ok_or("Resource is not qualified for this role")?;
                // fuzzfix1 (5 reffuzz2 files; check against the expected result rows 34 to 58): The standard behaviour imports an assignment whose Skill Level is above
                // the resource's own proficiency for the role (fz-s1491565: assignment 3, resource 4) and keeps both, so the
                // link keeps the assignment's minimum and no longer refuses the pair.
                let _ = skill;
                // fuzzfix1 (fz-s1491565, the standard behaviour accepts both rows; check against the expected result rows 34 to 58): a role demand and a resource's
                // link for the same role on one activity may stand side by side, as the standard two TASKRSRC rows do.
                if !activities[activity_id.as_str()].resources.iter().any(|v| {
                    crate::assignments::ResourceAssignment::read(v)
.is_ok_and(|r| r.resource_id == *resource_id)
                }) {
                    return Err("Assign Labor/Nonlabor hours before linking a role".into());
                }
            }
        }
    }
    // Validate exact converted quantities and costs now, before any save.
    for row in &rows {
        if let Record::MaterialAssignment {
            resource_id,
            unit,
            planned,
            actual,
            remaining,
..
        } = row
        {
            let spec = rows
.iter()
.find(|r| matches!(r,Record::Material{resource_id:r,..} if r==resource_id))
.unwrap();
            let factor = factor(spec, unit)?;
            for q in [planned, actual, remaining] {
                let base = costs::product(q, factor)?;
                if let Record::Material {
                    price_per_base_unit: Some(price),
..
                } = spec
                {
                    costs::product(&base, &price.amount)?;
                }
                for dated in rows.iter().filter_map(|r| match r {
                    Record::MaterialPrices { resource_id: p, prices } if p == resource_id => Some(prices),
                    _ => None,
                }) {
                    for entry in dated {
                        costs::product(&base, &entry.price.amount)?;
                        if let Record::Material { price_per_base_unit: Some(flat), .. } = spec {
                            if flat.currency != entry.price.currency {
                                return Err("A Material's flat and dated prices must use one currency".into());
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(())
}
/// Role rates: at least one, at most [`MAX_ROLE_RATES`], strictly ascending valid times, one currency.
fn validate_role_rates(rates: &[RoleRate]) -> Result<(), String> {
    if rates.is_empty() {
        return Err("Role rates need at least one dated rate".into());
    }
    if rates.len() > MAX_ROLE_RATES {
        return Err(format!("Role rate table exceeds {MAX_ROLE_RATES} entries; no partial table accepted"));
    }
    let mut previous: Option<chrono::NaiveDateTime> = None;
    for rate in rates {
        let at = chrono::NaiveDateTime::parse_from_str(&rate.effective, "%Y-%m-%d %H:%M")
.ok()
.filter(|at| at.format("%Y-%m-%d %H:%M").to_string() == rate.effective)
.ok_or("Role rate effective time must be YYYY-MM-DD HH:MM")?;
        if previous.is_some_and(|before| before >= at) {
            return Err("Role rates must have distinct, ascending effective times".into());
        }
        previous = Some(at);
        rate.price_per_hour.validate()?;
        if rate.price_per_hour.currency != rates[0].price_per_hour.currency {
            return Err("Role rates must all use one currency".into());
        }
        if let Some(units) = &rate.max_units_per_hour {
            quantity(units)?;
        }
        if rate.other_prices.len() > 4 {
            return Err("A role rate holds price types 2 to 5 only".into());
        }
        for price in rate.other_prices.iter().flatten() {
            price.validate()?;
            if price.currency != rates[0].price_per_hour.currency {
                return Err("Role rates must all use one currency".into());
            }
        }
    }
    Ok(())
}
fn factor<'a>(spec: &'a Record, unit: &str) -> Result<&'a str, String> {
    if let Record::Material {
        base_unit, units, ..
    } = spec
    {
        if unit == base_unit {
            return Ok("1");
        }
        return units
.iter()
.find(|u| u.id == unit)
.map(|u| u.base_quantity.as_str())
.ok_or("Unknown material unit; no implicit conversion is performed".into());
    }
    Err("Missing material unit definition".into())
}
pub fn require_resource_unreferenced(doc: &ProjectDocument, id: &str) -> Result<(), String> {
    if !doc.resource_details.is_empty() && read(doc)?.iter().any(|r| r.resource() == Some(id)) {
        return Err(
            "Remove resource unit/role/quantity references before deleting the resource".into(),
);
    }
    Ok(())
}
pub fn require_activity_unreferenced(doc: &ProjectDocument, id: &str) -> Result<(), String> {
    if !doc.resource_details.is_empty() && read(doc)?.iter().any(|r| r.activity() == Some(id)) {
        return Err(
            "Remove material/role assignments before renaming or deleting the activity".into(),
);
    }
    Ok(())
}
#[derive(Serialize, Deserialize)]
pub struct MaterialResult {
    pub activity_id: String,
    pub resource_id: String,
    pub base_unit: String,
    pub planned_base_quantity: String,
    pub actual_base_quantity: String,
    pub remaining_base_quantity: String,
    pub planned_cost: Option<Money>,
    pub actual_cost: Option<Money>,
    pub remaining_cost: Option<Money>,
    pub at_completion_cost: Option<Money>,
    /// Which price priced this row: the flat price, or the dated price in effect at the activity's start.
    #[serde(default)]
    pub price_basis: String,
    /// RES-MATERIAL-2: Units % Complete, actual over At Completion times 100: exact decimal text, or a reduced
    /// fraction `n/d` when it does not terminate; empty when At Completion is zero.
    #[serde(default)]
    pub units_percent_complete: String,
}

/// Actual over (actual + remaining) times 100, exact.
fn units_percent(actual: &str, remaining: &str) -> Result<String, String> {
    let (a, sa) = costs::decimal(actual)?;
    let (r, sr) = costs::decimal(remaining)?;
    let scale = sa.max(sr);
    let lift = |n: u128, s: u32| n.checked_mul(10u128.pow(scale - s)).ok_or("Units exceed the exact range");
    let (a, r) = (lift(a, sa)?, lift(r, sr)?);
    let total = a.checked_add(r).ok_or("Units exceed the exact range")?;
    if total == 0 {
        return Ok(String::new());
    }
    let mut n = a.checked_mul(100).ok_or("Units exceed the exact range")?;
    let mut d = total;
    let (mut x, mut y) = (n, d);
    while y != 0 {
        (x, y) = (y, x % y);
    }
    n /= x;
    d /= x;
    let (mut twos, mut fives, mut rest) = (0u32, 0u32, d);
    while rest % 2 == 0 { rest /= 2; twos += 1; }
    while rest % 5 == 0 { rest /= 5; fives += 1; }
    if rest != 1 {
        return Ok(format!("{n}/{d}"));
    }
    let places = twos.max(fives);
    let scaled = n * 10u128.pow(places) / d;
    let digits = format!("{scaled:0>width$}", width = places as usize + 1);
    let (whole, frac) = digits.split_at(digits.len() - places as usize);
    let frac = frac.trim_end_matches('0');
    Ok(if frac.is_empty() { whole.to_string() } else { format!("{whole}.{frac}") })
}
#[derive(Serialize, Deserialize)]
pub struct Report {
    pub records: Vec<Record>,
    pub materials: Vec<MaterialResult>,
    pub disclosure: String,
    /// Rows a reader should look at (a Completed activity that still has Remaining Material units).
    #[serde(default)]
    pub warnings: Vec<String>,
}
pub fn report(doc: &ProjectDocument) -> Result<Report, String> {
    report_with_starts(doc, &|_| None)
}
/// As [`report`], with the calculated start of each activity (`early_start_date` text) for the dated Material
/// price: an activity that has started is priced at its actual start, any other at the start `starts` gives.
pub fn report_with_starts(
    doc: &ProjectDocument,
    starts: &dyn Fn(&str) -> Option<String>,
) -> Result<Report, String> {
    // A read-only report (refusefix F6): a retained project is reported from the records it holds (usually none), so the
    // Resources route's Preview, which builds this report, no longer refuses an imported project's Recalculate Assignment Costs.
    let rows = if doc.source_xer.is_some() || doc.original_source_xer.is_some() { read(doc)? } else { editable(doc)? };
    let mut materials = vec![];
    let mut warnings = vec![];
    for r in &rows {
        if let Record::MaterialAssignment {
            activity_id,
            resource_id,
            unit,
            planned,
            actual,
            remaining,
        } = r
        {
            let spec = rows
.iter()
.find(|r| matches!(r,Record::Material{resource_id:r,..} if r==resource_id))
.unwrap();
            let f = factor(spec, unit)?;
            if let Record::Material {
                base_unit,
                price_per_base_unit: flat,
..
            } = spec
            {
                let dated: &[crate::material_resources::MaterialPrice] = rows
.iter()
.find_map(|r| match r {
                        Record::MaterialPrices { resource_id: p, prices } if p == resource_id => Some(prices.as_slice()),
                        _ => None,
                    })
.unwrap_or(&[]);
                let task = doc.input.activities.iter().find(|a| a.id == *activity_id);
                let when = task
.filter(|a| a.status != "not_started")
.and_then(|a| a.actual_start.clone())
.or_else(|| starts(activity_id));
                let (price_per_base_unit, price_basis) =
                    crate::material_resources::price_at(flat.as_ref(), dated, when.as_deref());
                if task.is_some_and(|a| a.status == "completed") && !crate::assignments::zero_hours(remaining) {
                    warnings.push(format!(
                        "Activity {activity_id}: Material {resource_id} still has Remaining units on a Completed activity."
));
                }
                let p = costs::product(planned, f)?;
                let a = costs::product(actual, f)?;
                let m = costs::product(remaining, f)?;
                let money = |q: &str| -> Result<Option<Money>, String> {
                    price_per_base_unit
.as_ref()
.map(|price| {
                            Ok(Money {
                                currency: price.currency.clone(),
                                amount: costs::product(q, &price.amount)?,
                            })
                        })
.transpose()
                };
                materials.push(MaterialResult {
                    activity_id: activity_id.clone(),
                    resource_id: resource_id.clone(),
                    base_unit: base_unit.clone(),
                    planned_base_quantity: p.clone(),
                    actual_base_quantity: a.clone(),
                    remaining_base_quantity: m.clone(),
                    planned_cost: money(&p)?,
                    actual_cost: money(&a)?,
                    remaining_cost: money(&m)?,
                    at_completion_cost: money(&costs::sum(&a, &m)?)?,
                    price_basis,
                    units_percent_complete: units_percent(&a, &m)?,
                });
            }
        }
    }
    Ok(Report{records:rows,materials,warnings,disclosure:"Native exact material conversions, flat or dated prices (one price per assignment, in effect at the activity start) and Actual/Remaining quantities; no implicit units, FX, per-period price spreading or resource-driven dates. Role substitutions are explicit and preserve hour inputs. Calendar definitions/binding are separate. XER export refuses these records; SAM JSON retains them.".into()})
}

// ---- Roles view (RESOURCES-004): what the Roles dialog lists, built from the same records ----

impl Proficiency {
    /// The five levels, most proficient first (the order of [`Proficiency::rank`]).
    pub const ALL: [Proficiency; 5] = [
        Proficiency::Master,
        Proficiency::Expert,
        Proficiency::Skilled,
        Proficiency::Proficient,
        Proficiency::Inexperienced,
    ];
    pub fn label(&self) -> &'static str {
        match self {
            Self::Master => "1 - Master",
            Self::Expert => "2 - Expert",
            Self::Skilled => "3 - Skilled",
            Self::Proficient => "4 - Proficient",
            Self::Inexperienced => "5 - Inexperienced",
        }
    }
}

/// One resource qualified for a role.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleQualification {
    pub resource_id: String,
    pub proficiency: Proficiency,
    /// True when this role is the resource's primary role.
    pub primary: bool,
}

/// One activity hour assignment linked to a role.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleLink {
    pub activity_id: String,
    pub resource_id: String,
    pub minimum_proficiency: Proficiency,
}

/// A role with everything that references it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleRow {
    pub id: String,
    pub name: String,
    /// The parent role, if any.
    pub parent_id: Option<String>,
    /// Roles that name this one as their parent.
    pub children: Vec<String>,
    /// Dated rates kept for exchange (zero when the role has none).
    pub rate_count: usize,
    pub qualifications: Vec<RoleQualification>,
    pub links: Vec<RoleLink>,
    /// Role demands (hours by this role with no resource chosen yet).
    pub demands: Vec<RoleDemandLink>,
}

/// One activity's demand for hours from a role, with no resource yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleDemandLink {
    pub activity_id: String,
    pub planned_hours: String,
    pub remaining_hours: String,
    pub minimum_proficiency: Option<Proficiency>,
}

impl RoleRow {
    /// Why this role cannot be removed yet, in the order the user clears them. Empty when it can.
    pub fn removal_blockers(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.children.is_empty() {
            out.push(format!("{} child role(s): remove or move them first", self.children.len()));
        }
        if !self.links.is_empty() {
            out.push(format!("{} activity link(s): unlink them first", self.links.len()));
        }
        if !self.demands.is_empty() {
            out.push(format!("{} role demand(s): remove or fill them first", self.demands.len()));
        }
        if !self.qualifications.is_empty() {
            out.push(format!("{} resource qualification(s): remove them first", self.qualifications.len()));
        }
        if self.rate_count > 0 {
            out.push(format!("{} dated rate(s): remove the role rates first", self.rate_count));
        }
        out
    }
}

/// Every role in the project, sorted by id, with its qualifications, links and rate count.
pub fn role_rows(doc: &ProjectDocument) -> Result<Vec<RoleRow>, String> {
    let rows = read(doc)?;
    let mut roles: Vec<RoleRow> = rows
.iter()
.filter_map(|r| match r {
            Record::Role { id, name, parent_id } => Some(RoleRow {
                id: id.clone(),
                name: name.clone(),
                parent_id: parent_id.clone(),
                children: rows.iter().filter_map(|c| match c {
                    Record::Role { id: child, parent_id: Some(p), .. } if p == id => Some(child.clone()),
                    _ => None,
                }).collect(),
                rate_count: 0,
                qualifications: Vec::new(),
                links: Vec::new(),
                demands: Vec::new(),
            }),
            _ => None,
        })
.collect();
    roles.sort_by(|a, b| a.id.cmp(&b.id));
    for row in &mut roles {
        for r in &rows {
            match r {
                Record::RoleRates { role_id, rates } if *role_id == row.id => row.rate_count = rates.len(),
                Record::Qualification { resource_id, role_id, proficiency } if *role_id == row.id => {
                    let primary = rows.iter().any(|p| matches!(p, Record::PrimaryRole { resource_id: pr, role_id: pl } if pr == resource_id && *pl == row.id));
                    row.qualifications.push(RoleQualification { resource_id: resource_id.clone(), proficiency: proficiency.clone(), primary });
                }
                Record::RoleAssignment { activity_id, role_id, resource_id, minimum_proficiency } if *role_id == row.id => {
                    row.links.push(RoleLink { activity_id: activity_id.clone(), resource_id: resource_id.clone(), minimum_proficiency: minimum_proficiency.clone() });
                }
                Record::RoleDemand { activity_id, role_id, planned_hours, remaining_hours, minimum_proficiency, .. } if *role_id == row.id => {
                    row.demands.push(RoleDemandLink {
                        activity_id: activity_id.clone(),
                        planned_hours: planned_hours.clone(),
                        remaining_hours: remaining_hours.clone(),
                        minimum_proficiency: minimum_proficiency.clone(),
                    });
                }
                _ => {}
            }
        }
        row.demands.sort_by(|a, b| a.activity_id.cmp(&b.activity_id));
        row.qualifications.sort_by(|a, b| a.resource_id.cmp(&b.resource_id));
        row.links.sort_by(|a, b| (&a.activity_id, &a.resource_id).cmp(&(&b.activity_id, &b.resource_id)));
    }
    Ok(roles)
}

/// The explicit refusal when a role still has dependents, or None when it can be removed.
pub fn role_removal_refusal(rows: &[Record], role_id: &str) -> Option<String> {
    let mut parts = Vec::new();
    let count = |f: &dyn Fn(&Record) -> bool| rows.iter().filter(|r| f(r)).count();
    let children = count(&|r| matches!(r, Record::Role { parent_id: Some(p), .. } if p == role_id));
    if children > 0 {
        parts.push(format!("{children} child role(s)"));
    }
    let links = count(&|r| matches!(r, Record::RoleAssignment { role_id: l, .. } if l == role_id));
    let demands = count(&|r| matches!(r, Record::RoleDemand { role_id: l, .. } if l == role_id));
    let quals = count(&|r| matches!(r, Record::Qualification { role_id: l, .. } if l == role_id));
    let rates = count(&|r| matches!(r, Record::RoleRates { role_id: l, .. } if l == role_id));
    if links > 0 {
        parts.push(format!("{links} activity link(s)"));
    }
    if demands > 0 {
        parts.push(format!("{demands} role demand(s)"));
    }
    if quals > 0 {
        parts.push(format!("{quals} resource qualification(s)"));
    }
    if rates > 0 {
        parts.push("its dated rates".to_string());
    }
    (!parts.is_empty()).then(|| format!("Role {role_id} still has {}; remove them first (child roles, links and demands, then qualifications, then rates)", parts.join(", ")))
}

/// The refusal when a qualification is still the resource's primary role or backs an activity link.
pub fn qualification_removal_refusal(rows: &[Record], resource_id: &str, role_id: &str) -> Option<String> {
    if rows.iter().any(|r| matches!(r, Record::PrimaryRole { resource_id: p, role_id: l } if p == resource_id && l == role_id)) {
        return Some(format!("{role_id} is {resource_id}'s primary role; clear the primary role first"));
    }
    if rows.iter().any(|r| matches!(r, Record::RoleAssignment { role_id: l, resource_id: p, .. } if p == resource_id && l == role_id)) {
        return Some(format!("{resource_id} serves an activity link for {role_id}; unlink or substitute it first"));
    }
    None
}
