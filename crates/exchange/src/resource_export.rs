//! Resource, role and assignment tables for the original XER writer (EXCHANGE-002-RESOURCE-EXPORT).
//!
//! The writer emits what the reviewed resource copy admits and nothing else: Labor, Nonlabor and Material
//! resources with flat or dated prices, a unit of measure, hour assignments, Material quantities, roles with
//! dated role rates, resource-role links with proficiency, a primary role and role assignments. Anything
//! outside that profile is refused in plain words before a byte is written. Curves (catalog definitions and an
//! assignment's curve) are written as RSRCCURVDATA rows when their 21 weights make exact percentages; manual distributions, actuals, unit conversions and role-only assignments have no table here; an assignment's cost-account link is its TASKRSRC acct_id.
use sam_domain::{
    assignments::{AssignmentKind, ResourceAssignment},
    costs::{self, Money},
    resource_details::{self, Proficiency, Record},
    resource_distribution::AssignmentDistribution,
    workspace::{LocalResource, ProjectDocument, ResourceType},
};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) type Row = Vec<(&'static str, String)>;

/// resource and role short names (the IDs a person types) hold 20 characters.
const MAX_SHORT_NAME: usize = 20;
const MAX_NAME: usize = 100;

macro_rules! row {
    ($($key:literal => $value:expr),* $(,)?) => { vec![$(($key, ($value).to_string())),*] };
}

#[derive(Default)]
pub(crate) struct ResourceTables {
    pub currency: Vec<Row>,
    pub units: Vec<Row>,
    pub roles: Vec<Row>,
    pub resources: Vec<Row>,
    pub resource_roles: Vec<Row>,
    pub rates: Vec<Row>,
    pub role_rates: Vec<Row>,
    /// SHIFT and SHIFTPER rows of the shift catalog (STRUCTURE-013).
    pub shifts: Vec<Row>,
    pub shift_periods: Vec<Row>,
    /// RSRCCURVDATA rows: catalog curves and the curves assignments use (EXCHANGE-002 curves).
    pub curves: Vec<Row>,
    pub assignments: Vec<Row>,
    /// Per activity ID: (labor planned, labor remaining, equipment planned, equipment remaining) hours.
    pub task_quantities: BTreeMap<String, [String; 4]>,
    /// Per activity ID: (labor actual, equipment actual) hours, regular and overtime (PROGRESS-C, B08).
    pub task_actuals: BTreeMap<String, [String; 2]>,
    /// Per activity ID: the RSRC.rsrc_id of its primary resource (TASK.rsrc_id).
    pub primary_resources: BTreeMap<String, usize>,
}

fn text(value: &str, max: usize, label: &str) -> Result<(), String> {
    if value.trim().is_empty() || value.chars().count() > max || value.chars().any(char::is_control) {
        return Err(format!("{label}: XER needs 1..{max} characters without control characters"));
    }
    Ok(())
}

/// Quantity times price, shown with at least the price's decimal places (the standard behaviour writes costs as 800.0000).
fn cost(quantity: &str, price: &str) -> Result<String, String> {
    let product = costs::product(quantity, price)?;
    let scale = |text: &str| text.split_once('.').map_or(0, |(_, fraction)| fraction.len());
    let missing = scale(price).saturating_sub(scale(&product));
    Ok(match (missing, product.contains('.')) {
        (0, _) => product,
        (n, true) => format!("{product}{}", "0".repeat(n)),
        (n, false) => format!("{product}.{}", "0".repeat(n)),
    })
}

/// Units per hour of an assignment without a fixed rate (B18, EXCHANGE-001): `units` over `minutes` of duration, as
/// The standard behaviour writes TASKRSRC.target_qty_per_hr and remain_qty_per_hr: the quotient of its double arithmetic (units over
/// files hold 15 significant digits, not the 8 places B18 read from ppmSchema.xml's DATASCALE). A zero duration states
/// no rate: 0.
fn units_per_hour(units: &str, minutes: u32) -> Result<String, String> {
    if minutes == 0 {
        return Ok("0".into());
    }
    costs::decimal(units)?;
    let units: f64 = units.parse().map_err(|_| format!("Units {units:?} are not a number"))?;
    Ok(crate::xer_calculated::compat_number(units / (f64::from(minutes) / 60.0)))
}

fn level(proficiency: &Proficiency) -> u8 {
    proficiency.rank()
}

/// True when the document holds anything the resource tables must carry.
pub(crate) fn has_resource_data(doc: &ProjectDocument) -> bool {
    !doc.resource_directory.is_empty()
        || !doc.resource_details.is_empty()
        || doc.input.activities.iter().any(|a| !a.resources.is_empty())
}

pub(crate) fn build(
    doc: &ProjectDocument, currency: &str, task_ids: &BTreeMap<&str, usize>, calendar_ids: &BTreeMap<&str, usize>,
) -> Result<ResourceTables, String> {
    let mut tables = ResourceTables {
        currency: vec![], units: vec![], roles: vec![], resources: vec![], resource_roles: vec![], rates: vec![],
        role_rates: vec![], shifts: vec![], shift_periods: vec![], curves: vec![], assignments: vec![], task_quantities: BTreeMap::new(),
        task_actuals: BTreeMap::new(),
        primary_resources: BTreeMap::new(),
    };
    if !has_resource_data(doc) {
        return Ok(tables);
    }
    let details = resource_details::read(doc)?;
    resource_details::validate(doc)?;
    // Every record kind is either written below or refused here; none is dropped without a word.
    // Written: Role, RoleRates, Material, MaterialAssignment, Qualification, PrimaryRole, RoleAssignment, RoleDemand.
    // Curves: a catalog curve and an assignment's curve share one RSRCCURVDATA row per identity.
    let mut curve_ids: BTreeMap<String, (usize, Vec<u32>)> = BTreeMap::new();
    for record in &details {
        if let Record::Curve { id, name, weights } = record {
            add_curve(&mut tables.curves, &mut curve_ids, id, name, weights)?;
        }
    }
    let data_date = doc.input.project.data_date.as_str();
    // The assignments' cost-account links (the standard assignment Cost Account, TASKRSRC acct_id), as the ACCOUNT table numbers
    // the accounts.
    let account_ids = if doc.resource_cost_accounts.is_empty() {
        BTreeMap::new()
    } else {
        crate::project_export::accounts::exported_ids(doc)?
    };
    let mut assignment_accounts: BTreeMap<(String, String), String> = BTreeMap::new();
    for link in sam_domain::resource_cost_accounts::read(doc)? {
        let number = account_ids.get(&link.account_id)
.ok_or_else(|| format!("Assignment {} / {}: cost account {} is not in the project's cost accounts", link.activity_id, link.resource_id, link.account_id))?;
        assignment_accounts.insert((link.activity_id, link.resource_id), number.to_string());
    }
    // A flat SAM price has no effective date; needs one that is already in effect, so it starts with the project.
    let start = doc.input.project.planned_start.as_str().min(data_date);
    tables.currency.push(row![
        "curr_id" => 1, "decimal_digit_cnt" => 2, "curr_symbol" => currency, "decimal_symbol" => ".",
        "digit_group_symbol" => ",", "pos_curr_fmt_type" => "#1.1", "neg_curr_fmt_type" => "(#1.1)",
        "curr_type" => currency, "curr_short_name" => currency, "group_digit_cnt" => 3, "base_exch_rate" => 1
    ]);
    // Roles.
    let mut role_ids: BTreeMap<&str, usize> = BTreeMap::new();
    let role_rows: Vec<(&str, &str, Option<&str>)> = details.iter().filter_map(|r| match r {
        Record::Role { id, name, parent_id } => Some((id.as_str(), name.as_str(), parent_id.as_deref())),
        _ => None,
    }).collect();
    let mut short_names = BTreeSet::new();
    for (index, (id, name, parent)) in role_rows.iter().enumerate() {
        text(id, MAX_SHORT_NAME, "XER Role ID")?;
        text(name, MAX_NAME, "XER Role Name")?;
        if !short_names.insert(id.to_ascii_lowercase()) {
            return Err("Role IDs repeat when letter case is ignored; source role IDs are unique.".into());
        }
        role_ids.insert(id, 5001 + index);
        // The parent's ROLES row is numbered by its place in the stored order (validated defined and acyclic).
        let parent_role = match parent {
            Some(parent) => role_rows.iter().position(|(other, _, _)| other == parent)
.map(|at| (5001 + at).to_string())
.ok_or_else(|| format!("Role {id}: the parent role {parent} is not defined."))?,
            None => String::new(),
        };
        tables.roles.push(row![
            "role_id" => 5001 + index, "parent_role_id" => parent_role, "seq_num" => index, "role_name" => name,
            "role_short_name" => id, "pobs_id" => "", "def_cost_qty_link_flag" => "Y", "cost_qty_type" => "QT_Hour",
            "role_descr" => ""
        ]);
    }
    // Shifts: one SHIFT row per catalog shift and one SHIFTPER row per period (shift_start_hr_num).
    let mut shift_ids: BTreeMap<&str, usize> = BTreeMap::new();
    let mut period_ids: BTreeMap<(&str, u8), usize> = BTreeMap::new();
    let mut next_period = 9001;
    for record in &details {
        if let Record::Shift { id, name, period_starts } = record {
            text(name, MAX_NAME, "XER Shift Name")?;
            let shift_id = 8001 + shift_ids.len();
            shift_ids.insert(id, shift_id);
            tables.shifts.push(row!["shift_id" => shift_id, "shift_name" => name]);
            for start in period_starts {
                period_ids.insert((id, *start), next_period);
                tables.shift_periods.push(row!["shift_period_id" => next_period, "shift_id" => shift_id, "shift_start_hr_num" => start]);
                next_period += 1;
            }
        }
    }
    // Role rates.
    let mut next_role_rate = 6001;
    for record in &details {
        if let Record::RoleRates { role_id, rates } = record {
            let role = role_ids[role_id.as_str()];
            for rate in rates {
                // Price types 2 to 5; an unpriced type is written 0.0000, as the standard behaviour stores no empty price.
                let other = |k: usize| rate.other_prices.get(k).and_then(Option::as_ref).map_or("0.0000", |m| m.amount.as_str()).to_string();
                if rate.other_prices.iter().flatten().any(|m| m.currency != currency) {
                    return Err(format!("Role {role_id}: its price types 2 to 5 are not in the export currency {currency}."));
                }
                if rate.price_per_hour.currency != currency {
                    return Err(format!("Role {role_id}: its rates are in {} but the export currency is {currency}; source role rates have no currency of their own.", rate.price_per_hour.currency));
                }
                tables.role_rates.push(row![
                    "role_rate_id" => next_role_rate, "role_id" => role,
                    "max_qty_per_hr" => rate.max_units_per_hour.as_deref().unwrap_or(""),
                    "cost_per_qty" => rate.price_per_hour.amount, "start_date" => rate.effective,
                    "shift_period_id" => "", "cost_per_qty2" => other(0), "cost_per_qty3" => other(1),
                    "cost_per_qty4" => other(2), "cost_per_qty5" => other(3)
                ]);
                next_role_rate += 1;
            }
        }
    }
    // Units of measure (Material base units; SAM unit conversions have no table).
    let mut unit_ids: BTreeMap<&str, usize> = BTreeMap::new();
    let mut base_units: Vec<&str> = Vec::new();
    for record in &details {
        if let Record::Material { resource_id, base_unit, units, .. } = record {
            if !units.is_empty() {
                return Err(format!("Material {resource_id}: source units of measure have no conversion factors; remove the unit conversions or keep the project as SAM JSON."));
            }
            base_units.push(base_unit);
        }
    }
    base_units.sort_unstable();
    base_units.dedup();
    for (index, unit) in base_units.iter().enumerate() {
        text(unit, 20, "XER Unit of measure")?;
        unit_ids.insert(unit, 1 + index);
        tables.units.push(row!["unit_id" => 1 + index, "seq_num" => index + 1, "unit_name" => unit, "unit_abbrev" => unit]);
    }
    // Resources, links, rates.
    let resources: Vec<&LocalResource> = doc.resource_directory.iter().collect();
    let mut resource_ids: BTreeMap<&str, usize> = BTreeMap::new();
    let primary: BTreeMap<&str, &str> = details.iter().filter_map(|r| match r {
        Record::PrimaryRole { resource_id, role_id } => Some((resource_id.as_str(), role_id.as_str())),
        _ => None,
    }).collect();
    let material_specs: BTreeMap<&str, (&str, &Option<Money>)> = details.iter().filter_map(|r| match r {
        Record::Material { resource_id, base_unit, price_per_base_unit, .. } => Some((resource_id.as_str(), (base_unit.as_str(), price_per_base_unit))),
        _ => None,
    }).collect();
    // RES-MATERIAL-2: a Material's dated prices (sam_material_prices_v1) become dated RSRCRATE rows after its base
    // price, as the standard behaviour holds a resource's price changes.
    let material_dated: BTreeMap<&str, &Vec<sam_domain::material_resources::MaterialPrice>> = details.iter().filter_map(|r| match r {
        Record::MaterialPrices { resource_id, prices } => Some((resource_id.as_str(), prices)),
        _ => None,
    }).collect();
    let mut next_rate = 4001;
    let mut resource_short = BTreeSet::new();
    // RSRC.rsrc_notes (X11: MPX resource notes and the resource notes route). Written only when a resource has
    // notes, so a project without them writes the same RSRC columns as before. The value is a memo, encoded as
    // the notebook writer encodes a plain note (project_export/memo_tables.rs); unverified against an import.
    let any_notes = resources.iter().any(|r| r.notes.is_some());
    for (index, resource) in resources.iter().enumerate() {
        text(&resource.id, MAX_SHORT_NAME, "XER Resource ID")?;
        text(&resource.name, MAX_NAME, "XER Resource Name")?;
        if !resource_short.insert(resource.id.to_ascii_lowercase()) {
            return Err("Resource IDs repeat when letter case is ignored; source resource IDs are unique.".into());
        }
        // A resource calendar is written as its CALENDAR row (CA_Rsrc, or a Global CA_Base) and named by RSRC.clndr_id.
        let calendar = match resource.calendar_id.as_deref() {
            None => String::new(),
            Some(name) => {
                let found = doc.input.calendars().find(|c| c.id == name)
.ok_or_else(|| format!("Resource {}: its calendar {name:?} is not in the project.", resource.id))?;
                // An unclassified calendar a resource uses is written as Global (project_export/calendars.rs).
                if !matches!(found.calendar_type, None | Some(sam_domain::calendars::CalendarType::Resource | sam_domain::calendars::CalendarType::Global)) {
                    return Err(format!("Resource {}: calendar {name:?} must be a Resource or Global calendar to be written as a resource calendar.", resource.id));
                }
                calendar_ids.get(name).map(ToString::to_string)
.ok_or_else(|| format!("Resource {}: calendar {name:?} is not exported.", resource.id))?
            }
        };
        let id = 3001 + index;
        resource_ids.insert(&resource.id, id);
        let kind = match resource.resource_type {
            ResourceType::Labor => "RT_Labor",
            ResourceType::Nonlabor => "RT_Equip",
            ResourceType::Material => "RT_Mat",
        };
        let primary_role = match primary.get(resource.id.as_str()) {
            Some(role) => role_ids[role].to_string(),
            None => String::new(),
        };
        let unit = if resource.resource_type == ResourceType::Material {
            let (unit, _) = material_specs.get(resource.id.as_str())
.ok_or_else(|| format!("Material {}: define its unit and price before export.", resource.id))?;
            unit_ids[unit].to_string()
        } else {
            String::new()
        };
        let notes = match resource.notes.as_deref() {
            Some(text) => {
                let value = sam_domain::rich_text::to_compat_memo(&sam_domain::rich_text::from_plain(text));
                if value.contains(['\t', '\r', '\n']) {
                    return Err(format!("XER Resource notes ({}): the value holds a tab or line break", resource.id));
                }
                value
            }
            None => String::new(),
        };
        let mut rsrc_row: Row = row![
            "rsrc_id" => id,
            // The resource hierarchy (B29).
            "parent_rsrc_id" => match &resource.parent_id {
                Some(parent) => resources.iter().position(|r| r.id == *parent).map(|i| (3001 + i).to_string())
.ok_or_else(|| format!("Resource {}: its parent {parent} is not exported.", resource.id))?,
                None => String::new(),
            },
            "clndr_id" => calendar, "role_id" => primary_role,
            "shift_id" => match &resource.shift {
                Some(carried) => shift_ids.get(carried.shift_id.as_str()).map(ToString::to_string)
.ok_or_else(|| format!("Resource {}: shift {} is not defined.", resource.id, carried.shift_id))?,
                None => String::new(),
            },
            "rsrc_seq_num" => index, "rsrc_name" => resource.name, "rsrc_short_name" => resource.id,
            "email_addr" => resource.contact.as_ref().map(|c| c.email.clone()).unwrap_or_default(),
            "employee_code" => resource.contact.as_ref().map(|c| c.employee_id.clone()).unwrap_or_default(),
            "office_phone" => resource.contact.as_ref().map(|c| c.office_phone.clone()).unwrap_or_default(),
            "rsrc_title_name" => resource.contact.as_ref().map(|c| c.title.clone()).unwrap_or_default(),
            "def_qty_per_hr" => 1, "cost_qty_type" => "QT_Hour", "ot_factor" => resource.overtime_factor.as_deref().unwrap_or(""), "active_flag" => if resource.active == Some(false) { "N" } else { "Y" },
            "auto_compute_act_flag" => "Y", "def_cost_qty_link_flag" => "Y", "ot_flag" => if resource.overtime_factor.is_some() { "Y" } else { "N" }, "curr_id" => 1,
            "unit_id" => unit, "rsrc_type" => kind
        ];
        if any_notes {
            rsrc_row.push(("rsrc_notes", notes));
        }
        tables.resources.push(rsrc_row);
        // Rates.
        // Price types 2 to 5 (an unpriced type is written 0.0000, as the standard behaviour stores no empty price).
        let rate_row_in = |rate_id: usize, effective: &str, price: &str, capacity: &str, others: &[Option<Money>], period: &str| -> Row {
            let other = |k: usize| others.get(k).and_then(Option::as_ref).map_or("0.0000", |m| m.amount.as_str()).to_string();
            row![
                "rsrc_rate_id" => rate_id, "rsrc_id" => id, "max_qty_per_hr" => capacity, "cost_per_qty" => price,
                "start_date" => effective, "shift_period_id" => period, "cost_per_qty2" => other(0),
                "cost_per_qty3" => other(1), "cost_per_qty4" => other(2), "cost_per_qty5" => other(3)
            ]
        };
        let rate_row = |rate_id: usize, effective: &str, price: &str, capacity: &str, others: &[Option<Money>]| -> Row {
            rate_row_in(rate_id, effective, price, capacity, others, "")
        };
        if let Some(carried) = &resource.shift {
            // A shifted resource: one rate row per shift period at each effective date (STRUCTURE-013).
            for rate in &carried.rates {
                if rate.price_per_hour.currency != currency || rate.other_prices.iter().flatten().any(|m| m.currency != currency) {
                    return Err(format!("Resource {}: a shift rate is not in the export currency {currency}.", resource.id));
                }
                let period = period_ids.get(&(carried.shift_id.as_str(), rate.period_start))
.ok_or_else(|| format!("Resource {}: shift {} has no period starting at hour {}.", resource.id, carried.shift_id, rate.period_start))?;
                tables.rates.push(rate_row_in(
                    next_rate, &rate.effective, &rate.price_per_hour.amount, rate.max_units_per_hour.as_deref().unwrap_or(""),
                    &rate.other_prices, &period.to_string(),
));
                next_rate += 1;
            }
        } else         if resource.resource_type == ResourceType::Material {
            let (_, price) = material_specs[resource.id.as_str()];
            let price = price.as_ref().ok_or_else(|| format!("Material {}: XER needs a price per unit.", resource.id))?;
            if price.currency != currency {
                return Err(format!("Material {}: its price is in {} but the export currency is {currency}.", resource.id, price.currency));
            }
            if resource.flat_price_per_hour.is_some() || !resource.dated_prices.is_empty()
                || resource.capacity_units_per_hour.is_some() || !resource.dated_capacities.is_empty()
            {
                return Err(format!("Material {}: a Material resource has no hourly price or capacity in the XER writer.", resource.id));
            }
            let dated = material_dated.get(resource.id.as_str()).map(|v| v.as_slice()).unwrap_or(&[]);
            // The base price starts with the project unless a dated price already takes effect then.
            if !dated.iter().any(|d| d.effective.as_str() <= start) {
                tables.rates.push(rate_row(next_rate, start, &price.amount, "", &[]));
                next_rate += 1;
            }
            for d in dated {
                if d.price.currency != currency {
                    return Err(format!("Material {}: a dated price is in {} but the export currency is {currency}.", resource.id, d.price.currency));
                }
                tables.rates.push(rate_row(next_rate, &d.effective, &d.price.amount, "", &[]));
                next_rate += 1;
            }
        } else {
            let capacity_flat = resource.capacity_units_per_hour.as_deref().unwrap_or("");
            match (&resource.flat_price_per_hour, resource.dated_prices.is_empty(), resource.dated_capacities.is_empty()) {
                (Some(price), true, true) => {
                    if price.currency != currency {
                        return Err(format!("Resource {}: its price is in {} but the export currency is {currency}.", resource.id, price.currency));
                    }
                    // A flat SAM price has no effective date; needs one, so it starts with the project.
                    tables.rates.push(rate_row(next_rate, start, &price.amount, capacity_flat, &[]));
                    next_rate += 1;
                }
                // A flat price with dated capacities (resources 006): The standard behaviour keeps price and capacity on one rate row, so the flat price
                // is repeated on a row at each capacity's effective time; the flat capacity (if any) holds from the project's start
                // until the first one.
                (Some(price), true, false) => {
                    if price.currency != currency {
                        return Err(format!("Resource {}: its price is in {} but the export currency is {currency}.", resource.id, price.currency));
                    }
                    if !resource.dated_capacities.iter().any(|c| c.effective.as_str() <= start) {
                        tables.rates.push(rate_row(next_rate, start, &price.amount, capacity_flat, &[]));
                        next_rate += 1;
                    }
                    for capacity in &resource.dated_capacities {
                        tables.rates.push(rate_row(next_rate, &capacity.effective, &price.amount, capacity.units_per_hour.as_str(), &[]));
                        next_rate += 1;
                    }
                }
                (None, false, dated_capacity_empty) => {
                    let times: Vec<&str> = resource.dated_prices.iter().map(|p| p.effective.as_str()).collect();
                    if !dated_capacity_empty && resource.dated_capacities.iter().map(|c| c.effective.as_str()).collect::<Vec<_>>() != times {
                        return Err(format!("Resource {}: dated prices and dated capacities start at different times; XER keeps price and capacity on one rate row.", resource.id));
                    }
                    for (position, price) in resource.dated_prices.iter().enumerate() {
                        if price.price_per_hour.currency != currency {
                            return Err(format!("Resource {}: a dated price is in {} but the export currency is {currency}.", resource.id, price.price_per_hour.currency));
                        }
                        let capacity = if dated_capacity_empty { capacity_flat } else { resource.dated_capacities[position].units_per_hour.as_str() };
                        if price.other_prices.iter().flatten().any(|m| m.currency != currency) {
                            return Err(format!("Resource {}: a price type 2 to 5 is not in the export currency {currency}.", resource.id));
                        }
                        tables.rates.push(rate_row(next_rate, &price.effective, &price.price_per_hour.amount, capacity, &price.other_prices));
                        next_rate += 1;
                    }
                }
                // No price: a resource may have no rate. With no capacity either, no rate row is
                // written; a flat capacity is written on one rate row starting with the project, at price 0.
                (None, true, true) => {
                    if !capacity_flat.is_empty() {
                        tables.rates.push(rate_row(next_rate, start, "0", capacity_flat, &[]));
                        next_rate += 1;
                    }
                }
                _ => return Err(format!("Resource {}: the XER writer needs one flat price, or dated prices (with dated capacities at the same times); a flat price with dated capacities, or both kinds of price, cannot be written as XER rates.", resource.id)),
            }
        }
    }
    // Resource-role links.
    let mut links: Vec<(&str, &str, &Proficiency)> = details.iter().filter_map(|r| match r {
        Record::Qualification { resource_id, role_id, proficiency } => Some((resource_id.as_str(), role_id.as_str(), proficiency)),
        _ => None,
    }).collect();
    links.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    for (resource, role, proficiency) in links {
        tables.resource_roles.push(row!["rsrc_id" => resource_ids[resource], "role_id" => role_ids[role], "skill_level" => level(proficiency)]);
    }
    // Assignments.
    let role_links: Vec<(&str, &str, &str, &Proficiency)> = details.iter().filter_map(|r| match r {
        Record::RoleAssignment { activity_id, role_id, resource_id, minimum_proficiency } =>
            Some((activity_id.as_str(), resource_id.as_str(), role_id.as_str(), minimum_proficiency)),
        _ => None,
    }).collect();
    let resource_by_id: BTreeMap<&str, &LocalResource> = resources.iter().map(|r| (r.id.as_str(), *r)).collect();
    let mut activities: Vec<_> = doc.input.activities.iter().collect();
    activities.sort_by(|a, b| a.id.cmp(&b.id));
    let mut next_assignment = 7001;
    // The price the standard behaviour stores on the assignment: its override, else the assignment's price type at the rate row in
    // effect at the Data Date (a flat price is price type 1 only).
    let data_date_price = |resource: &LocalResource, assignment: &ResourceAssignment| -> Result<Money, String> {
        let pricing = assignment.pricing.clone().unwrap_or_default();
        if pricing.override_price_per_hour.is_some() {
            // The 22.12 release imports every spelling of an Override source as the resource's own rates (reference cases).
            return Err(format!("Resource {}: an override price on an assignment has no XER spelling; clear it first.", resource.id));
        }
        if pricing.rate_role.is_some() {
            // Rate Source Role (ST_Role): the role's price row in effect at the Data Date, in the assignment's type.
            return pricing.role_prices.iter().filter(|p| p.effective.as_str() <= data_date).next_back()
.and_then(|p| p.price_of_type(pricing.price_type).cloned())
.ok_or_else(|| format!("Resource {}: no price of type {} of role {} is in effect at the Data Date.", resource.id, pricing.price_type, pricing.rate_role.as_deref().unwrap_or_default()));
        }
        if let Some(price) = &resource.flat_price_per_hour {
            if pricing.price_type != 1 {
                return Err(format!("Resource {}: a flat price has no price type {}.", resource.id, pricing.price_type));
            }
            return Ok(price.clone());
        }
        if let Some(carried) = &resource.shift {
            // A shifted resource's assignment is priced from the period covering the Data Date's hour (inferred; the
            use chrono::Timelike;
            let hour = chrono::NaiveDateTime::parse_from_str(data_date, "%Y-%m-%d %H:%M").map_err(|e| e.to_string())?.hour();
            let starts: Vec<u8> = sam_domain::shifts::catalog(doc).iter().find(|s| s.id == carried.shift_id)
.map(|s| s.period_starts.clone()).unwrap_or_default();
            let period = sam_domain::shifts::period_covering(&starts, hour);
            return carried.rates.iter().filter(|r| r.effective.as_str() <= data_date && Some(r.period_start) == period).next_back()
.and_then(|r| if pricing.price_type == 1 { Some(r.price_per_hour.clone()) }
                    else { r.other_prices.get(usize::from(pricing.price_type) - 2).and_then(Option::as_ref).cloned() })
.ok_or_else(|| format!("Resource {}: no price of type {} is in effect at the Data Date.", resource.id, pricing.price_type));
        }
        // A resource with no price at all is priced 0, as the standard behaviour keeps a resource with no rate.
        if resource.dated_prices.is_empty() {
            return Ok(Money { currency: currency.to_owned(), amount: "0".into() });
        }
        resource.dated_prices.iter().filter(|p| p.effective.as_str() <= data_date).next_back()
.and_then(|p| p.price_of_type(pricing.price_type).cloned())
.ok_or_else(|| format!("Resource {}: no price of type {} is in effect at the Data Date.", resource.id, pricing.price_type))
    };
    // holds one, so earlier exports keep their exact columns.
    let dated = activities.iter().flat_map(|a| &a.resources).filter_map(|v| ResourceAssignment::read(v).ok())
.any(|r| r.actual_start.is_some() || r.actual_finish.is_some())
        || details.iter().any(|r| matches!(r, Record::RoleDemand { actual_start, actual_finish, .. } if actual_start.is_some() || actual_finish.is_some()));
    for activity in activities {
        let task = task_ids[activity.id.as_str()];
        let mut quantities = [String::from("0"), String::from("0"), String::from("0"), String::from("0")];
        let mut actuals = [String::from("0"), String::from("0")];
        let mut used_resources = BTreeSet::new();
        for value in &activity.resources {
            if !ResourceAssignment::recognized(value) {
                return Err(format!("Activity {}: an assignment that SAM does not recognize cannot be written.", activity.id));
            }
            let assignment = ResourceAssignment::read(value)?;
            if assignment.kind != AssignmentKind::LocalHours {
                return Err(format!("Activity {}: only explicit-hour assignments are written.", activity.id));
            }
            let curve_ref = match &assignment.distribution {
                None => String::new(),
                Some(AssignmentDistribution::Curve { curve_id, curve_name, weights, .. }) => {
                    add_curve(&mut tables.curves, &mut curve_ids, curve_id, curve_name, weights)?.to_string()
                }
                Some(AssignmentDistribution::Manual { .. }) => {
                    return Err(format!("Activity {}: a manual hourly distribution has no XER table; XER holds curves only.", activity.id));
                }
            };
            let resource = resource_by_id.get(assignment.resource_id.as_str())
.ok_or_else(|| format!("Activity {}: it assigns resource {} which is not in the directory.", activity.id, assignment.resource_id))?;
            if assignment.primary {
                tables.primary_resources.insert(activity.id.clone(), resource_ids[resource.id.as_str()]);
            }
            if resource.resource_type == ResourceType::Material {
                return Err(format!("Activity {}: Material {} has hour assignments; Material uses quantities.", activity.id, resource.id));
            }
            if !used_resources.insert(assignment.resource_id.clone()) {
                return Err(format!("Activity {}: resource {} is assigned twice.", activity.id, resource.id));
            }
            let price = data_date_price(resource, &assignment)?;
            let mut roles_here = role_links.iter().filter(|l| l.0 == activity.id && l.1 == resource.id);
            let role = roles_here.next();
            if roles_here.next().is_some() {
                return Err(format!("Activity {}: resource {} serves several roles; a source assignment holds one role.", activity.id, resource.id));
            }
            let rate_role = assignment.pricing.as_ref().and_then(|p| p.rate_role.as_deref());
            let (role_id, skill) = match (rate_role, role) {
                (Some(priced), Some((_, _, role, minimum))) if priced != *role => {
                    let _ = minimum;
                    return Err(format!("Activity {}: resource {} is priced from role {priced} but serves role {role}; a source assignment holds one role.", activity.id, resource.id));
                }
                (_, Some((_, _, role, minimum))) => (role_ids[role].to_string(), level(minimum).to_string()),
                (Some(priced), None) => (
                    role_ids.get(priced).ok_or_else(|| format!("Activity {}: role {priced} is not in the role list.", activity.id))?.to_string(),
                    String::new(),
),
                (None, None) => (String::new(), String::new()),
            };
            let planned = &assignment.planned_units_hours;
            let remaining = &assignment.remaining_units_hours;
            // TASKRSRC Units/Time (B18): a fixed rate is written as held; otherwise the standard derivation, the
            // units over the activity's duration (planned over the original duration, remaining over the
            // remaining duration).
            // A remaining Units/Time the standard behaviour held apart (real-expressway, the 7.0 release) is written as held beside it.
            let (planned_per_hour, remaining_per_hour) = match assignment.fixed_units_per_hour.as_deref() {
                Some(rate) => (rate.to_string(), assignment.remaining_units_per_hour.as_deref().unwrap_or(rate).to_string()),
                None => (
                    units_per_hour(planned, activity.duration_hours.minutes())?,
                    units_per_hour(remaining, activity.remaining_duration_hours.unwrap_or(activity.duration_hours).minutes())?,
),
            };
            let (mut planned_cost, mut remaining_cost) = (cost(planned, &price.amount)?, cost(remaining, &price.amount)?);
            // A Planned Cost held apart from the units (Global Change; cost_qty_link_flag N): written as held.
            let held = assignment.held_costs();
            if let Some((held_planned, held_remaining)) = &held {
                let in_currency = |m: &sam_domain::costs::Money| -> Result<String, String> {
                    if m.currency != price.currency {
                        return Err(format!("Activity {}: the planned cost of {} is in {}, not the export currency {}.", activity.id, resource.id, m.currency, price.currency));
                    }
                    cost("1", &format!("{}{}", m.amount, if m.amount.contains('.') { "" } else { ".0000" }))
                };
                planned_cost = in_currency(held_planned)?;
                remaining_cost = match held_remaining {
                    Some(m) => in_currency(m)?,
                    None => return Err(format!("Activity {}: the planned cost of {} is held apart from its units and its actual cost is in another currency, so its remaining cost is not derived.", activity.id, resource.id)),
                };
            }
            let slot = if resource.resource_type == ResourceType::Labor { 0 } else { 2 };
            quantities[slot] = costs::sum(&quantities[slot], planned)?;
            quantities[slot + 1] = costs::sum(&quantities[slot + 1], remaining)?;
            // Assignment progress (B08): TASKRSRC act_reg_qty and act_ot_qty, and their costs. An entered actual cost is
            // written as held (in the export currency); otherwise the actual units are priced as the remaining ones.
            let actual_regular = assignment.actual_units_hours.clone().unwrap_or_else(|| "0".into());
            let actual_overtime = assignment.actual_overtime_units_hours.clone().unwrap_or_else(|| "0".into());
            let regular_cost = match &assignment.actual_cost {
                Some(c) if c.currency == price.currency => c.amount.clone(),
                Some(c) => return Err(format!("Activity {}: the actual cost of {} is in {}, not the export currency {}.", activity.id, resource.id, c.currency, price.currency)),
                None => cost(&actual_regular, &price.amount)?,
            };
            let factor = assignment.overtime_factor.clone().or_else(|| resource.overtime_factor.clone()).unwrap_or_else(|| "1".into());
            let overtime_cost = cost(&costs::product(&actual_overtime, &factor)?, &price.amount)?;
            let worked = costs::sum(&actual_regular, &actual_overtime)?;
            let actual_slot = if resource.resource_type == ResourceType::Labor { 0 } else { 1 };
            actuals[actual_slot] = costs::sum(&actuals[actual_slot], &worked)?;
            tables.assignments.push(assignment_row(
                next_assignment, task, &role_id, resource_ids[resource.id.as_str()], &skill,
                (planned, remaining, &planned_per_hour, &remaining_per_hour), &price.amount, (&planned_cost, &remaining_cost),
                if resource.resource_type == ResourceType::Labor { "RT_Labor" } else { "RT_Equip" },
));
            if let Some(last) = tables.assignments.last_mut() {
                if let Some(cell) = last.iter_mut().find(|(k, _)| *k == "curv_id") {
                    cell.1 = curve_ref;
                }
                if held.is_some() {
                    if let Some(cell) = last.iter_mut().find(|(k, _)| *k == "cost_qty_link_flag") {
                        cell.1 = "N".into();
                    }
                }
                // Drive Activity Dates: N is a nondriving assignment.
                if !assignment.drives_activity {
                    if let Some(cell) = last.iter_mut().find(|(k, _)| *k == "rollup_dates_flag") {
                        cell.1 = "N".into();
                    }
                }
                // The assignment's price type (RESOURCES-008) and overtime factor.
                let price_type = assignment.pricing.as_ref().map_or(1, |p| p.price_type);
                let rate_type = if price_type == 1 { "COST_PER_QTY".to_string() } else { format!("COST_PER_QTY{price_type}") };
                if let Some(cell) = last.iter_mut().find(|(k, _)| *k == "rate_type") {
                    cell.1 = rate_type.into();
                }
                if rate_role.is_some() {
                    if let Some(cell) = last.iter_mut().find(|(k, _)| *k == "cost_per_qty_source_type") {
                        cell.1 = "ST_Role".into();
                    }
                }
                if let Some(cell) = last.iter_mut().find(|(k, _)| *k == "ot_factor") {
                    cell.1 = assignment.overtime_factor.clone().unwrap_or_default().into();
                }
                if let (Some(account), Some(cell)) = (
                    assignment_accounts.get(&(activity.id.clone(), resource.id.clone())),
                    last.iter_mut().find(|(k, _)| *k == "acct_id"),
) {
                    cell.1 = account.clone().into();
                }
                for (key, value) in [("act_reg_qty", &actual_regular), ("act_ot_qty", &actual_overtime), ("act_reg_cost", &regular_cost), ("act_ot_cost", &overtime_cost)] {
                    if let Some(cell) = last.iter_mut().find(|(k, _)| *k == key) {
                        cell.1 = value.clone().into();
                    }
                }
                if dated {
                    last.push(("act_start_date", assignment.actual_start.clone().unwrap_or_default()));
                    last.push(("act_end_date", assignment.actual_finish.clone().unwrap_or_default()));
                }
            }
            next_assignment += 1;
        }
        for record in &details {
            if let Record::MaterialAssignment { activity_id, resource_id, unit, planned, actual, remaining } = record {
                if *activity_id != activity.id {
                    continue;
                }
                let (base, price) = material_specs[resource_id.as_str()];
                if unit != base {
                    return Err(format!("Activity {activity_id}: Material {resource_id} is in unit {unit}, not its base unit {base}; XER has no unit conversion."));
                }
                let price = price.as_ref().ok_or("Material price is missing.")?;
                let (planned_cost, remaining_cost) = (cost(planned, &price.amount)?, cost(remaining, &price.amount)?);
                tables.assignments.push(assignment_row(
                    next_assignment, task, "", resource_ids[resource_id.as_str()], "",
                    (planned, remaining, "0", "0"), &price.amount, (&planned_cost, &remaining_cost), "RT_Mat",
));
                // Material progress (B08): the actual quantity and its cost at the Material price.
                let actual_cost = cost(actual, &price.amount)?;
                if let Some(last) = tables.assignments.last_mut() {
                    for (key, value) in [("act_reg_qty", actual), ("act_reg_cost", &actual_cost)] {
                        if let Some(cell) = last.iter_mut().find(|(k, _)| *k == key) {
                            cell.1 = value.clone();
                        }
                    }
                }
                next_assignment += 1;
            }
        }
        // Role demands (EXCHANGE-003-ROLE-ONLY-ASSIGNMENT): an assignment by role without a resource. prices it
        // from the role's rate in effect at the Data Date; SAM keeps hours only, so no units per time are written
        // and the demand hours stay out of the activity's work totals.
        for record in &details {
            if let Record::RoleDemand { activity_id, role_id, planned_hours, remaining_hours, minimum_proficiency, actual_hours, actual_cost, actual_start, actual_finish } = record {
                if *activity_id != activity.id {
                    continue;
                }
                let rates: Vec<&sam_domain::resource_details::RoleRate> = details.iter().filter_map(|r| match r {
                    Record::RoleRates { role_id: r, rates } if r == role_id => Some(rates),
                    _ => None,
                }).flatten().collect();
                let price = if rates.is_empty() {
                    "0.0000".to_string()
                } else {
                    let rate = rates.iter().filter(|r| r.effective.as_str() <= data_date).next_back()
.ok_or_else(|| format!("Role {role_id}: no role rate is in effect at the Data Date, so the demand on {activity_id} cannot be priced."))?;
                    if rate.price_per_hour.currency != currency {
                        return Err(format!("Role {role_id}: its rates are in {} but the export currency is {currency}.", rate.price_per_hour.currency));
                    }
                    rate.price_per_hour.amount.clone()
                };
                let (planned_cost, remaining_cost) = (cost(planned_hours, &price)?, cost(remaining_hours, &price)?);
                // The 25.12 release (opdiff2 od-b-asgrole, ENG.ENG.SITE on a 56-hour activity): the hours of a role-only assignment
                // are in the activity's labor work quantities, and its Units / Time is its hours over the activity's
                // duration (1 for 56 hours on 56).
                quantities[0] = costs::sum(&quantities[0], planned_hours)?;
                quantities[1] = costs::sum(&quantities[1], remaining_hours)?;
                let per_hour = |hours: &str, duration: sam_domain::schedule::Hours| -> String {
                    let (h, d) = (hours.trim().parse::<f64>().unwrap_or(0.0), f64::from(duration.minutes()) / 60.0);
                    if d <= 0.0 { return "0".into(); }
                    let text = format!("{:.6}", h / d);
                    text.trim_end_matches('0').trim_end_matches('.').to_owned()
                };
                let remaining_duration = activity.remaining_duration_hours.unwrap_or(activity.duration_hours);
                let (planned_per_hour, remaining_per_hour) = (per_hour(planned_hours, activity.duration_hours), per_hour(remaining_hours, remaining_duration));
                let skill = minimum_proficiency.as_ref().map(level).map(|n| n.to_string()).unwrap_or_default();
                // Actual hours of the role (act_reg_qty), priced at the role's rate unless an actual cost was kept, and
                // the assignment's own actual dates.
                let actual = actual_hours.clone().unwrap_or_else(|| "0".into());
                let actual_cost_text = match actual_cost { Some(c) => cost("1", c)?, None => cost(&actual, &price)? };
                actuals[0] = costs::sum(&actuals[0], &actual)?;
                let mut row = assignment_row(
                    next_assignment, task, &role_ids[role_id.as_str()].to_string(), 0, &skill,
                    (planned_hours, remaining_hours, &planned_per_hour, &remaining_per_hour), &price, (&planned_cost, &remaining_cost), "RT_Labor",
);
                for cell in row.iter_mut() {
                    match cell.0 {
                        "rsrc_id" => cell.1 = String::new(),
                        "cost_per_qty_source_type" => cell.1 = "ST_Role".into(),
                        "act_reg_qty" => cell.1 = actual.clone().into(),
                        "act_reg_cost" => cell.1 = actual_cost_text.clone().into(),
                        _ => {}
                    }
                }
                if actual_start.is_some() || actual_finish.is_some() {
                    row.push(("act_start_date", actual_start.clone().unwrap_or_default()));
                    row.push(("act_end_date", actual_finish.clone().unwrap_or_default()));
                }
                tables.assignments.push(row);
                next_assignment += 1;
            }
        }
        tables.task_quantities.insert(activity.id.clone(), quantities);
        tables.task_actuals.insert(activity.id.clone(), actuals);
    }
    // Material and role rows take the two date columns empty, so every TASKRSRC row has the same columns.
    if dated {
        for row in &mut tables.assignments {
            if !row.iter().any(|(k, _)| *k == "act_start_date") {
                row.push(("act_start_date", String::new()));
                row.push(("act_end_date", String::new()));
            }
        }
    }
    Ok(tables)
}

#[allow(clippy::too_many_arguments)]
fn assignment_row(
    id: usize, task: usize, role: &str, resource: usize, skill: &str,
    (planned, remaining, planned_per_hour, remaining_per_hour): (&str, &str, &str, &str), price: &str,
    (planned_cost, remaining_cost): (&str, &str), kind: &str,
) -> Row {
    row![
        "taskrsrc_id" => id, "task_id" => task, "proj_id" => 1000, "cost_qty_link_flag" => "Y", "role_id" => role,
        "acct_id" => "", "rsrc_id" => resource, "pobs_id" => "", "skill_level" => skill, "remain_qty" => remaining,
        "target_qty" => planned, "remain_qty_per_hr" => remaining_per_hour, "target_lag_drtn_hr_cnt" => 0,
        "target_qty_per_hr" => planned_per_hour, "act_ot_qty" => 0, "act_reg_qty" => 0, "relag_drtn_hr_cnt" => 0,
        "ot_factor" => "", "cost_per_qty" => price, "target_cost" => planned_cost, "act_reg_cost" => "0.0000",
        "act_ot_cost" => "0.0000", "remain_cost" => remaining_cost, "rollup_dates_flag" => "Y",
        "ts_pend_act_end_flag" => "N", "rate_type" => "COST_PER_QTY", "act_this_per_cost" => "0.0000",
        "act_this_per_qty" => 0, "curv_id" => "", "rsrc_type" => kind, "cost_per_qty_source_type" => "ST_Rsrc"
    ]
}

/// Register a curve and return its RSRCCURVDATA id. The same identity must always carry the same weights.
/// The standard behaviour writes 21 percentages (one per 5 percent of the duration) that sum to 100; SAM keeps density weights,
/// so a curve is written only when every weight is an exact multiple of the total/1,000,000 percent (four
/// decimals). Anything else is refused rather than rounded.
fn add_curve(
    rows: &mut Vec<Row>, ids: &mut BTreeMap<String, (usize, Vec<u32>)>, id: &str, name: &str, weights: &[u32],
) -> Result<usize, String> {
    if let Some((number, known)) = ids.get(id) {
        if known != weights {
            return Err(format!("Curve {id}: it is used with two different sets of weights; source curve IDs name one curve."));
        }
        return Ok(*number);
    }
    text(name, MAX_NAME, "XER Curve name")?;
    sam_domain::resource_distribution::validate_curve(name, weights)?;
    let total: u64 = weights.iter().map(|w| u64::from(*w)).sum();
    let mut row: Row = vec![];
    let number = 8001 + ids.len();
    row.push(("curv_id", number.to_string()));
    row.push(("curv_name", name.to_string()));
    row.push(("default_flag", "N".to_string()));
    const NAMES: [&str; 21] = [
        "pct_usage_0", "pct_usage_1", "pct_usage_2", "pct_usage_3", "pct_usage_4", "pct_usage_5", "pct_usage_6",
        "pct_usage_7", "pct_usage_8", "pct_usage_9", "pct_usage_10", "pct_usage_11", "pct_usage_12", "pct_usage_13",
        "pct_usage_14", "pct_usage_15", "pct_usage_16", "pct_usage_17", "pct_usage_18", "pct_usage_19", "pct_usage_20",
    ];
    for (index, weight) in weights.iter().enumerate() {
        // percent with four decimals = weight * 1_000_000 / total (hundred-thousandths of a percent, scaled 10^4).
        let scaled = u64::from(*weight) * 1_000_000;
        if scaled % total != 0 {
            return Err(format!("Curve {id}: its weights do not divide into exact four-decimal percentages, so the XER writer would have to round; adjust the weights or keep the project as SAM JSON."));
        }
        let hundredths = scaled / total; // percent * 10^4
        row.push((NAMES[index], format!("{}.{:04}", hundredths / 10_000, hundredths % 10_000)));
    }
    rows.push(row);
    ids.insert(id.to_string(), (number, weights.to_vec()));
    Ok(number)
}
