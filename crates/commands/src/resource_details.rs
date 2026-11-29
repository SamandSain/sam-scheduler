use crate::{Result, assignments};
use sam_domain::{
    assignments::ResourceAssignment,
    resource_details::{self, Edit, Record},
    workspace::ProjectDocument,
};
/// Plain-words refusals for material records against the enterprise dictionary: a material price must name a
/// dictionary currency, and when the dictionary lists units of measure (ships it empty) a material's base
/// unit and units must be on that list.
pub fn dictionary_refusals(rows: &[Record], dictionary: &sam_domain::currencies::Dictionary) -> Vec<String> {
    let mut lines = Vec::new();
    for row in rows {
        if let Record::MaterialPrices { resource_id, prices } = row {
            for price in prices.iter().map(|p| &p.price).filter(|m| !dictionary.knows(&m.currency)) {
                lines.push(format!("Material {resource_id} has a dated price in {}, which is not in the currency dictionary.", price.currency));
                break;
            }
        }
        if let Record::Material { resource_id, base_unit, units, price_per_base_unit } = row {
            if let Some(price) = price_per_base_unit {
                if !dictionary.knows(&price.currency) {
                    lines.push(format!("Material {resource_id} is priced in {}, which is not in the currency dictionary.", price.currency));
                }
            }
            if !dictionary.units.is_empty() {
                for unit in std::iter::once(base_unit).chain(units.iter().map(|u| &u.id)) {
                    if !dictionary.has_unit(unit) {
                        lines.push(format!("Material {resource_id} uses unit {unit}, which is not in the units of measure list."));
                    }
                }
            }
        }
    }
    lines
}

/// `apply`, then the dictionary rules above; nothing is kept if either refuses.
pub fn apply_with_dictionary(
    doc: &mut ProjectDocument,
    edit: Edit,
    dictionary: &sam_domain::currencies::Dictionary,
) -> Result<()> {
    let mut staged = doc.clone();
    apply(&mut staged, edit)?;
    let refusals = dictionary_refusals(&resource_details::editable(&staged)?, dictionary);
    if !refusals.is_empty() {
        return Err(refusals.join(" "));
    }
    *doc = staged;
    Ok(())
}

/// Estimate role-only demand using the role's primary rate at the project's Data Date.
pub fn role_demand_cost(
    rates: &[resource_details::RoleRate],
    data_date: &str,
    hours: &str,
) -> Result<Option<sam_domain::costs::Money>> {
    resource_details::role_rate_at(rates, data_date).map(|rate| {
        Ok(sam_domain::costs::Money {
            currency: rate.price_per_hour.currency.clone(),
            amount: sam_domain::costs::product(hours, &rate.price_per_hour.amount)?,
        })
    }).transpose()
}

pub fn apply(doc: &mut ProjectDocument, edit: Edit) -> Result<()> {
    // Assignments priced from a role (Rate Source Role) follow the role's prices when they are saved or removed.
    let touched_role = match &edit {
        Edit::Save { record: Record::RoleRates { role_id, .. }, .. } => Some(role_id.clone()),
        Edit::Remove { key } => key.strip_prefix("role-rates:").map(str::to_owned),
        _ => None,
    };
    let mut rows = resource_details::editable(doc)?;
    let before_links: Vec<Record> = rows.iter().filter(|r| matches!(r, Record::RoleAssignment { .. })).cloned().collect();
    match edit {
        Edit::Save { record, replace } => {
            let index = rows.iter().position(|r| r.key() == record.key());
            if index.is_some() != replace {
                return Err(
                    "Choose a new resource detail or explicitly replace an existing key".into(),
);
            }
            if let Some(i) = index {
                if let (
                    Record::Material {
                        resource_id,
                        base_unit: old,
                        units: before,
..
                    },
                    Record::Material {
                        base_unit: new,
                        units: after,
..
                    },
) = (&rows[i], &record)
                {
                    if (old!=new||before!=after)&&rows.iter().any(|r|matches!(r,Record::MaterialAssignment{resource_id:r,..} if r==resource_id)){return Err("Remove material assignments before changing unit definitions; no implicit quantity reinterpretation".into());}
                }
                rows[i] = record;
            } else {
                rows.push(record);
            }
        }
        Edit::Remove { key } => {
            let i = rows
.iter()
.position(|r| r.key() == key)
.ok_or("Unknown resource detail key")?;
            if let Record::Role { id, .. } = &rows[i] {
                if let Some(refusal) = resource_details::role_removal_refusal(&rows, id) {
                    return Err(refusal);
                }
                sam_domain::structure_codes::require_role_unreferenced(doc, id)?;
            }
            if let Record::Shift { id, .. } = &rows[i] {
                if let Some(refusal) = crate::shifts::removal_refusal(doc, id) {
                    return Err(refusal);
                }
            }
            if let Record::Qualification { resource_id, role_id, .. } = &rows[i] {
                if let Some(refusal) = resource_details::qualification_removal_refusal(&rows, resource_id, role_id) {
                    return Err(refusal);
                }
            }
            rows.remove(i);
        }
        Edit::MaterialProgress { activity_id, resource_id, entry } => {
            let status = doc
.input
.activities
.iter()
.find(|a| a.id == activity_id)
.ok_or("Unknown activity")?
.status
.clone();
            let i = rows
.iter()
.position(|r| matches!(r, Record::MaterialAssignment { activity_id: a, resource_id: m, .. } if *a == activity_id && *m == resource_id))
.ok_or("No Material assignment matches the activity and resource")?;
            if let Record::MaterialAssignment { actual, remaining, .. } = &mut rows[i] {
                let (new_actual, new_remaining) =
                    sam_domain::material_resources::progress(&status, actual, remaining, &entry)?;
                *actual = new_actual;
                *remaining = new_remaining;
            }
        }
        Edit::SubstituteRole {
            activity_id,
            role_id,
            from_resource_id,
            to_resource_id,
        } => {
            if from_resource_id == to_resource_id {
                return Err("Select a different substitute resource".into());
            }
            let i=rows.iter().position(|r|matches!(r,Record::RoleAssignment{activity_id:a,role_id:role,resource_id,..} if a==&activity_id&&role==&role_id&&resource_id==&from_resource_id)).ok_or("Role assignment no longer matches the expected resource")?;
            if rows.iter().filter(|r|matches!(r,Record::RoleAssignment{activity_id:a,resource_id,..} if a==&activity_id&&resource_id==&from_resource_id)).count()!=1{return Err("Resource hours serve multiple role links; unlink them before substitution".into());}
            assignments::require_assignment_edit(doc, &activity_id)?;
            let a = doc
.input
.activities
.iter_mut()
.find(|a| a.id == activity_id)
.ok_or("Unknown activity")?;
            if a.resources
.iter()
.any(|v| v["resource_id"] == to_resource_id)
            {
                return Err("Substitute resource is already assigned; implicit assignment merging is refused".into());
            }
            let value = a
.resources
.iter_mut()
.find(|v| v["resource_id"] == from_resource_id)
.ok_or("Resource is not assigned to this activity")?;
            let mut assignment = ResourceAssignment::read(value)?;
            assignment.resource_id = to_resource_id.clone();
            *value = serde_json::to_value(assignment).map_err(|e| e.to_string())?;
            if let Record::RoleAssignment { resource_id, .. } = &mut rows[i] {
                *resource_id = to_resource_id;
            }
        }
        Edit::FillRoleDemand { activity_id, role_id, resource_id } => {
            let i = rows
.iter()
.position(|r| matches!(r, Record::RoleDemand { activity_id: a, role_id: l, .. } if *a == activity_id && *l == role_id))
.ok_or("No role demand matches the activity and role")?;
            let minimum = match &rows[i] {
                Record::RoleDemand { minimum_proficiency, .. } => minimum_proficiency.clone(),
                _ => None,
            };
            let own = rows
.iter()
.find_map(|r| match r {
                    Record::Qualification { resource_id: p, role_id: l, proficiency } if *p == resource_id && *l == role_id => Some(proficiency.clone()),
                    _ => None,
                })
.ok_or("The resource does not hold this role; add the qualification before filling the demand")?;
            // A demand with no stated minimum is filled at the resource's own proficiency.
            rows[i] = Record::RoleAssignment {
                activity_id,
                role_id,
                resource_id,
                minimum_proficiency: minimum.unwrap_or(own),
            };
        }
    }
    // F34-2: a link a SAM edit adds or changes must meet the assignment's minimum proficiency. files may hold a link
    // below it (fz-s1491565), so the shared validation admits it for imports and only edits are held to the rule.
    for row in &rows {
        if let Record::RoleAssignment { activity_id, role_id, resource_id, minimum_proficiency } = row {
            if before_links.iter().any(|b| serde_json::to_value(b).ok() == serde_json::to_value(row).ok()) {
                continue;
            }
            let own = rows.iter().find_map(|r| match r {
                Record::Qualification { resource_id: p, role_id: l, proficiency } if p == resource_id && l == role_id => Some(proficiency),
                _ => None,
            });
            if own.is_some_and(|own| own.rank() > minimum_proficiency.rank()) {
                return Err(format!("Resource {resource_id} does not meet the minimum proficiency of the {role_id} link on activity {activity_id}"));
            }
        }
    }
    doc.resource_details = rows
.iter()
.map(serde_json::to_value)
.collect::<std::result::Result<_, _>>()
.map_err(|e| e.to_string())?;
    if let Some(role) = touched_role {
        crate::costs::refresh_role_priced_assignments(doc, &role)?;
    }
    resource_details::validate(doc)
}

/// True when the activity holds a Material quantity record.
pub(crate) fn holds_material(doc: &ProjectDocument, activity_id: &str) -> Result<bool> {
    if doc.resource_details.is_empty() {
        return Ok(false);
    }
    Ok(resource_details::editable(doc)?
.iter()
.any(|r| matches!(r, Record::MaterialAssignment { activity_id: a, .. } if a == activity_id)))
}

/// RES-MATERIAL-2: when an activity is finished through the progress commands, each of its Material quantities
/// keeps its At Completion, all of it actual and none remaining (RES-MATERIAL kept the entered remaining and warned).
/// No-op when the activity has no Material assignment with remaining quantity.
pub(crate) fn finish_material(doc: &mut ProjectDocument, activity_id: &str) -> Result<()> {
    if doc.resource_details.is_empty() {
        return Ok(());
    }
    let mut rows = resource_details::editable(doc)?;
    let mut changed = false;
    for row in &mut rows {
        if let Record::MaterialAssignment { activity_id: a, actual, remaining, .. } = row
            && a == activity_id
            && !sam_domain::assignments::zero_hours(remaining)
        {
            *actual = sam_domain::costs::sum(actual, remaining)?;
            *remaining = "0".into();
            changed = true;
        }
    }
    if !changed {
        return Ok(());
    }
    doc.resource_details = rows.iter().map(serde_json::to_value).collect::<std::result::Result<_, _>>().map_err(|e| e.to_string())?;
    resource_details::validate(doc)
}


#[cfg(test)]
#[test]
fn role_demand_prices_exact_hours_at_the_effective_primary_rate() {
    let rate = |effective: &str, amount: &str| resource_details::RoleRate {
        effective: effective.into(),
        price_per_hour: sam_domain::costs::Money { currency: "CAD".into(), amount: amount.into() },
        max_units_per_hour: None,
        other_prices: vec![],
    };
    let rates = [rate("2027-01-01 08:00", "7.25"), rate("2027-02-01 08:00", "9.5")];
    assert!(role_demand_cost(&rates, "2027-01-01 07:59", "0.125").unwrap().is_none());
    let cost = role_demand_cost(&rates, "2027-02-01 08:00", "0.125").unwrap().unwrap();
    assert_eq!((cost.currency.as_str(), cost.amount.as_str()), ("CAD", "1.1875"));
}
